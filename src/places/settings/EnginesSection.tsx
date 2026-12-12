/**
 * Settings › Engines: llama.cpp and stable-diffusion.cpp, one row each
 * (`EngineRow`, the GUI face of `gglib config llama` and `gglib config
 * sd`). The system checks are Diagnostics › System's.
 *
 * @module places/settings/EnginesSection
 */

import type { FC } from 'react';
import { EngineRow } from './EngineRow';

export const EnginesSection: FC = () => (
  <>
    <EngineRow kind="llama" />
    <EngineRow kind="stable_diffusion" />
  </>
);
