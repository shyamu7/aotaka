import { defineConfig } from 'vite'

const dev = '127.0.0.1:5173'
const target = 'http://127.0.0.1:8765'

export default defineConfig({
  server: {
    host: '127.0.0.1',
    port: 5173,
    strictPort: true,
    cors: false,
    proxy: {
      '/api/': {
        target,
        changeOrigin: true,
        // Keep the API's same-origin restriction in development too.
        bypass(req) {
          if (req.headers.host !== dev ||
              ((req.headers.origin || req.method === 'POST') && req.headers.origin !== 'http://' + dev)) {
            return false
          }
          if (req.headers.origin) req.headers.origin = target
        },
      },
    },
  },
})
