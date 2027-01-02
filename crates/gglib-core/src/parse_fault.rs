//! What a log line says of JSON that could not be read.
//!
//! serde's own error quotes what it found: for a string where a struct was
//! wanted it reads `invalid type: string "…"`, with the whole string. That
//! string is a client's, a model's or an engine's, so a log line prints a
//! [`ParseFault`] in the error's place: the kind of fault and where it was.
//! The one who sent the text may still be told serde's words.

use std::fmt;

use serde_json::error::Category;

/// A `serde_json` error as its kind and position, with nothing of the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseFault {
    category: Category,
    line: usize,
    column: usize,
}

impl From<&serde_json::Error> for ParseFault {
    fn from(error: &serde_json::Error) -> Self {
        Self {
            category: error.classify(),
            line: error.line(),
            column: error.column(),
        }
    }
}

impl fmt::Display for ParseFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.category {
            Category::Syntax => "not JSON",
            Category::Data => "JSON of the wrong shape",
            Category::Eof => "JSON that ends early",
            Category::Io => "unreadable",
        })?;
        // An error from a value already parsed has no place in a text.
        if self.line > 0 {
            write!(f, " at line {} column {}", self.line, self.column)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Debug, Deserialize)]
    struct Wanted {
        #[expect(dead_code, reason = "read by serde alone")]
        model: String,
    }

    /// serde's words for a string where a struct was wanted hold the string,
    /// and the fault's do not.
    #[test]
    fn a_string_where_a_struct_was_wanted_is_not_quoted() {
        let error = serde_json::from_str::<Wanted>(r#""PROMPT-SECRET""#).unwrap_err();
        assert!(error.to_string().contains("PROMPT-SECRET"), "{error}");
        let said = ParseFault::from(&error).to_string();
        assert_eq!(said, "JSON of the wrong shape at line 1 column 15");
    }

    #[test]
    fn each_kind_of_fault_is_named() {
        let said = |text: &str| {
            ParseFault::from(&serde_json::from_str::<Wanted>(text).unwrap_err()).to_string()
        };
        assert_eq!(said("{ broken }"), "not JSON at line 1 column 3");
        assert_eq!(
            said(r#"{"model": "m""#),
            "JSON that ends early at line 1 column 13"
        );
        assert_eq!(
            said(r#"{"model": 7}"#),
            "JSON of the wrong shape at line 1 column 11"
        );
    }

    /// A value already parsed has no line to name.
    #[test]
    fn a_fault_in_a_parsed_value_names_no_place() {
        let value = serde_json::json!(["PROMPT-SECRET"]);
        let error = serde_json::from_value::<Vec<Wanted>>(value).unwrap_err();
        assert!(error.to_string().contains("PROMPT-SECRET"), "{error}");
        assert_eq!(
            ParseFault::from(&error).to_string(),
            "JSON of the wrong shape"
        );
    }
}
