import { route } from '@example/api'
import { button } from '@example/ui'

export const page = (): string => button(route(1))
