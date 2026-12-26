const http = require('node:http');

function handler(req, res) {
  if (req.url.split('?', 1)[0] !== '/health') {
    return res.writeHead(404).end();
  }
  if (req.method !== 'GET' && req.method !== 'HEAD') {
    return res.writeHead(405, { Allow: 'GET, HEAD' }).end();
  }
  res.writeHead(200, { 'Content-Type': 'application/json' });
  res.end(JSON.stringify({ status: 'ok' }));
}

if (require.main === module) {
  const port = Number(process.env.PORT || 8080);
  http.createServer(handler).listen(port, process.env.HOST || '127.0.0.1');
}

module.exports = handler;
