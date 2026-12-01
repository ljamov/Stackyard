// The place Stackyard Pro plugs into the window.
//
// This public copy is empty: built from source, Stackyard has every free
// feature and no Pro ones. The official installer replaces this folder with
// the Pro module from Stackyard's private repository, which fills `slots`.
// Keep the names in step with src/components/ProSlot.tsx.

import type { ComponentType } from "react";

/** Whether this build carries the Pro features (locked or not). */
export const PRO_INCLUDED = false;

/** Pro parts of the window, by slot name (see ProSlot.tsx). */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export const slots: Record<string, ComponentType<any>> = {};
