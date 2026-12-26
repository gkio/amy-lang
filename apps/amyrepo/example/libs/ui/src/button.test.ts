import { button } from './button.ts'

if (button('Pay') !== '<button>Pay</button>') throw new Error('the button is wrong')
