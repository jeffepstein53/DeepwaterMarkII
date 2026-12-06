// The widgets of every tab (each registers its own in ui/pages/<tab>/widgets.ts) and the custom tabs' page.
// Only this file lists the tabs that have widgets.
import { setBoardLoader } from '../shell/customtabs'
import '../pages/global/widgets'
import '../pages/news/widgets'

setBoardLoader(() => import('./CustomPage'))
