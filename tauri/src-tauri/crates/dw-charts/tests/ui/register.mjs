// node --import ./src-tauri/crates/dw-charts/tests/ui/register.mjs --test src-tauri/crates/dw-charts/tests/ui/
import { registerHooks } from 'node:module'
import { resolve, load } from './hooks.mjs'
registerHooks({ resolve, load })
