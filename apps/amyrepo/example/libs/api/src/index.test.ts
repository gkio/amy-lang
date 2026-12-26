import { route } from './index'

if (route(0) !== '/basket') throw new Error('the first route is wrong')
