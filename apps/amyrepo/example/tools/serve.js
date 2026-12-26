require('node:http').createServer((request, response) => response.end('hello')).listen(process.env.PORT ?? 0, () => console.log('ready'))
