// What pages may ask of the window without importing it: go to a page, open the options; the app shell's help and update
// windows plug in here (shellHooks.setHelp / setUpdate).
type Api = { navigate: (id: string) => void; openOptions: () => void }
let api: Api | null = null
let help: (topic?: string) => void = () => console.info('[shell] help window not built yet')
let update: () => void = () => console.info('[shell] update window not built yet')
export const shellHooks = {
  register(a: Api) { api = a; return () => { if (api === a) api = null } },
  /** Opens another page ("sources/sources"). */
  navigate(id: string) { api?.navigate(id) },
  openOptions() { api?.openOptions() },
  help(topic?: string) { help(topic) },
  update() { update() },
  setHelp(f: (topic?: string) => void) { help = f },
  setUpdate(f: () => void) { update = f },
}
