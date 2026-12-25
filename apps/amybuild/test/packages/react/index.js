'use strict'
// As React itself does it. Nobody may ask for the first one, which does not exist.
if (process.env.NODE_ENV === 'production') {
  module.exports = require('./production.js')
} else {
  module.exports = require('./development.js')
}
