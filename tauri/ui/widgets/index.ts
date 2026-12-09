// The widgets of every tab (each registers its own in ui/pages/<tab>/widgets.ts) and the custom tabs' page.
// Only this file lists the tabs that have widgets.
import { setBoardLoader } from '../shell/customtabs'
// the constructors first: the widget panel shows their section first
import './ctor'
import '../pages/global/widgets'
import '../pages/news/widgets'
import '../pages/economy/widgets'
import '../pages/geo/widgets'
import '../pages/positioning/widgets'
import '../pages/market/widgets'
import '../pages/account/widgets'
import '../pages/data/widgets'
import '../pages/ai/widgets'
import '../pages/sources/widgets'
import './bias'
import './equities'
import './quant'
import './investors'
import './useconomy'

setBoardLoader(() => import('./CustomPage'))
