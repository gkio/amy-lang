import { button } from './button'

if (button('Pay') !== '<button>Pay</button>') throw new Error('the button is wrong')
