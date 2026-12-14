// Pages of the "notes" tab: registerPage('notes/<sub>', () => import('./<sub>/<Page>'))
import { registerPage } from '../../shell/registry'
registerPage('notes/notes', () => import('./notes/NotesPage'))
