#!/usr/bin/env bash
#
# Validate every YAML file under .github/ for duplicate mapping keys: the
# workflows, and configuration such as the issue forms.
# Also checks that the workflow that moves the version, release-please.yml,
# re-locks the lockfiles rather than re-resolves them, through the
# lock-the-version action; that a workflow whose runs can skip every job
# sends those runs to a concurrency group of their own; and runs actionlint
# over the workflows.
#
# GitHub rejects a workflow file containing a duplicate key outright: the run is
# marked "failed because of a workflow file issue" and NO jobs start. That makes
# it invisible to CI itself — a broken ci.yml cannot run the job that would have
# caught it — so this check has to happen before the push.
#
# Most YAML parsers won't help: the spec says duplicate keys are invalid, but
# Psych's safe_load and PyYAML both silently keep the last one. Walking the raw
# node tree is what makes them visible.
#
# The files outside .github/workflows/ need it as much. Nothing reliably checks
# them before they take effect, and a parser that keeps the last duplicate
# would, for example, drop the first of two `ignore:` lists in a Dependabot
# config without a word.
set -euo pipefail

cd "$(dirname "$0")/.."

if ! command -v ruby >/dev/null 2>&1; then
  echo "⚠ ruby not found — skipping workflow YAML validation"
  exit 0
fi

ruby -ryaml -e '
bad = 0
files = Dir.glob(".github/**/*.{yml,yaml}").sort
files.each do |file|
  begin
    doc = YAML.parse(File.read(file))
  rescue Psych::SyntaxError => e
    puts "  \e[31m✗\e[0m #{file}: #{e.message}"
    bad += 1
    next
  end
  next unless doc

  walk = lambda do |node, path|
    if node.is_a?(Psych::Nodes::Mapping)
      seen = {}
      node.children.each_slice(2) do |k, v|
        key = (k.respond_to?(:value) ? k.value : k.to_s)
        if seen[key]
          puts "  \e[31m✗\e[0m #{file}:#{k.start_line + 1} duplicate key \x27#{key}\x27 in #{path.empty? ? "(root)" : path} (first seen at line #{seen[key]})"
          bad += 1
        end
        seen[key] = k.start_line + 1
        walk.call(v, "#{path}/#{key}")
      end
    elsif node.respond_to?(:children) && node.children
      node.children.each { |c| walk.call(c, path) }
    end
  end
  walk.call(doc, "")
end

count = files.length
if bad.zero?
  puts "\e[32m✓\e[0m no duplicate keys in #{count} YAML file(s) under .github"
else
  puts "\e[31m#{bad} problem(s) found — GitHub runs no jobs from a workflow like this, and nothing reliably reports one in any other file under .github\e[0m"
  exit 1
end
'

# ---------------------------------------------------------------------------
# The version workflows must re-lock the workspace, not re-resolve the graph
# ---------------------------------------------------------------------------
#
# `cargo generate-lockfile` throws Cargo.lock away and re-resolves every
# dependency against whatever the registry holds that minute, so a PR titled
# only as a version change carries third-party upgrades nobody reviewed.
# #975, "Bump version to 0.16.0", shipped exactly that: 36 third-party crates
# moved under that title, aws-lc-rs and tokio-rustls among them.
# `cargo update --workspace` re-locks only the workspace's own members, which
# is the whole job of a version change.
#
# Nothing else can catch a regression here. release-please.yml runs outside
# pull requests, after CI on main; its output is a bot commit whose diff is
# expected to touch the lockfiles, and a reviewer scanning a release PR has
# no reason to read 250 lockfile lines. The one-word edit that reintroduces
# it is invisible until it ships.
#
# It re-locks through the lock-the-version action, so the command is checked
# there, and the workflow is checked to run the action.

echo ""
echo "Checking the version workflow re-locks rather than re-resolves..."
lock_action=.github/actions/lock-the-version/action.yml
if [ ! -f "$lock_action" ]; then
    echo -e "\033[0;31m✗\033[0m $lock_action is missing. release-please.yml re-locks the"
    echo "  lockfiles through it; if it was renamed, rename it in this check too."
    exit 1
fi
if grep -qE '^[^#]*cargo[[:space:]]+generate-lockfile' "$lock_action"; then
    echo -e "\033[0;31m✗\033[0m $lock_action runs 'cargo generate-lockfile', which re-resolves every"
    echo "  dependency from scratch. A version change must move only the workspace's own"
    echo "  crates: use 'cargo update --workspace'. See the note in the action."
    grep -nE '^[^#]*cargo[[:space:]]+generate-lockfile' "$lock_action" | sed 's/^/    /'
    exit 1
fi
if ! grep -qE '^[^#]*cargo[[:space:]]+update[[:space:]]+--workspace' "$lock_action"; then
    echo -e "\033[0;31m✗\033[0m $lock_action no longer runs 'cargo update --workspace', so nothing"
    echo "  moves the workspace crate versions in Cargo.lock and 'cargo metadata --locked'"
    echo "  will fail the release PR."
    exit 1
fi
echo -e "\033[0;32m✓\033[0m $lock_action re-locks the workspace only"
workflow=.github/workflows/release-please.yml
if [ ! -f "$workflow" ]; then
    echo -e "\033[0;31m✗\033[0m $workflow is missing. It re-locks the lockfiles; if it was"
    echo "  renamed, rename it in this check too."
    exit 1
fi
if grep -qE '^[^#]*cargo[[:space:]]+(generate-lockfile|update)' "$workflow"; then
    echo -e "\033[0;31m✗\033[0m $workflow moves Cargo.lock itself. It re-locks through"
    echo "  $lock_action, which this check holds to 'cargo update --workspace'."
    grep -nE '^[^#]*cargo[[:space:]]+(generate-lockfile|update)' "$workflow" | sed 's/^/    /'
    exit 1
fi
if ! grep -qE '^[[:space:]]*uses:[[:space:]]*\./\.github/actions/lock-the-version[[:space:]]*$' "$workflow"; then
    echo -e "\033[0;31m✗\033[0m $workflow no longer runs the lock-the-version action, so nothing"
    echo "  moves the workspace crate versions in its lockfiles."
    exit 1
fi
echo -e "\033[0;32m✓\033[0m $workflow re-locks through lock-the-version"

# ---------------------------------------------------------------------------
# A run with nothing to do has a concurrency group of its own
# ---------------------------------------------------------------------------
#
# GitHub applies a workflow's `concurrency:` to a run whatever its jobs go on
# to do. A workflow whose entry job carries an `if:` has runs that skip every
# job, and in a group shared with the runs that do the work such a run cancels
# the one in progress, or takes the place of the one waiting, and then does
# nothing (#2480). So the group is written on the job's own condition:
#
#   group: ${{ (<the job's if>) && '<name>' || '<name>-nothing-to-do' }}
#
# Nothing else catches a plain group here, or a condition edited in one of
# the two places: each parses and lints, and the run it costs shows only as
# one more cancelled run. A job-level `concurrency:` is not read: a job that
# is skipped takes no part in its group.

echo ""
echo "Checking that a run with nothing to do has a concurrency group of its own..."
ruby -ryaml -e '
bad = 0
held = 0
# An expression as written, without the ${{ }} an `if:` may leave off.
bare = lambda { |text| text.to_s.strip.sub(/\A\$\{\{/, "").sub(/\}\}\z/, "").strip }
Dir.glob(".github/workflows/*.{yml,yaml}").sort.each do |file|
  parsed = YAML.parse(File.read(file))
  doc = parsed ? parsed.to_ruby : nil
  # An empty file, or one that is not a mapping, has no jobs to read here;
  # actionlint below says what is wrong with it.
  next unless doc.is_a?(Hash)
  jobs = doc["jobs"]
  block = doc["concurrency"]
  next unless jobs.is_a?(Hash) && block
  entry = jobs.select { |_, job| job.is_a?(Hash) && Array(job["needs"]).empty? }
  # A run can skip every job only when every job that waits for no other has
  # a condition of its own.
  next if entry.empty? || !entry.all? { |_, job| job.key?("if") }

  if entry.size > 1
    puts "  \e[31m✗\e[0m #{file}: #{entry.size} jobs (#{entry.keys.join(", ")}) each start on a condition, under one workflow-level concurrency group."
    puts "    This check reads one such job. Put the concurrency on the jobs, or teach the check the new shape."
    bad += 1
    next
  end

  name, job = entry.first
  condition = bare.call(job["if"])
  group = (block.is_a?(Hash) ? block["group"] : block).to_s.strip
  keyed = group.match(/\A\$\{\{\s*\((.*)\)\s*&&\s*\x27([^\x27]+)\x27\s*\|\|\s*\x27([^\x27]+)\x27\s*\}\}\z/m)
  if keyed.nil?
    puts "  \e[31m✗\e[0m #{file}: every run shares the concurrency group #{group}, and the #{name} job starts on a condition,"
    puts "    so a run that skips it cancels or displaces a run that does the work. Write the group as"
    puts "    ${{ (#{condition}) && \x27<name>\x27 || \x27<name>-nothing-to-do\x27 }}"
    bad += 1
  elsif keyed[3] != "#{keyed[2]}-nothing-to-do"
    puts "  \e[31m✗\e[0m #{file}: runs with nothing to do go to the concurrency group #{keyed[3]}."
    puts "    Name it #{keyed[2]}-nothing-to-do, so that it is no other workflow\x27s working group."
    bad += 1
  elsif keyed[1].strip != condition
    puts "  \e[31m✗\e[0m #{file}: the concurrency group and the #{name} job decide on different conditions:"
    puts "    group: #{keyed[1].strip}"
    puts "    job:   #{condition}"
    puts "    A run the job skips must be the run the group sends to #{keyed[3]}, and no other."
    bad += 1
  else
    held += 1
  end
end

if bad.zero?
  puts "\e[32m✓\e[0m #{held} workflow(s) whose runs can skip every job send those runs to a group of their own"
else
  exit 1
end
'

# ---------------------------------------------------------------------------
# actionlint, with shellcheck over every run: script
# ---------------------------------------------------------------------------
#
# A bad expression, a `needs:` naming a job that does not exist, an input a
# composite action does not declare, or a shell quoting slip in a step: each
# parses as YAML, so the check above passes it, and each shows only when the
# workflow runs. actionlint reads the workflows as GitHub will, and hands
# every run: script to shellcheck when shellcheck is on the PATH.
#
# CI's `enforcement` job installs actionlint, and the runner image carries
# shellcheck, so there the absence of either is a failure. Locally a missing
# one is skipped with a warning, as ruby is above:
# `brew install actionlint shellcheck`.

echo ""
echo "Linting the workflows with actionlint..."
if ! command -v actionlint >/dev/null 2>&1; then
    if [ -n "${GITHUB_ACTIONS:-}" ]; then
        echo -e "\033[0;31m✗\033[0m actionlint is not installed; the enforcement job installs it before this runs."
        exit 1
    fi
    echo "⚠ actionlint not found — skipping (brew install actionlint shellcheck)"
    exit 0
fi
if ! command -v shellcheck >/dev/null 2>&1; then
    if [ -n "${GITHUB_ACTIONS:-}" ]; then
        echo -e "\033[0;31m✗\033[0m shellcheck is not on the runner, so actionlint would check no run: script."
        exit 1
    fi
    echo "⚠ shellcheck not found — actionlint runs without it, so no run: script is checked"
fi
actionlint
echo -e "\033[0;32m✓\033[0m actionlint found nothing"
