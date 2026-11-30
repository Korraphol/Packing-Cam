import test from 'node:test'
import assert from 'node:assert/strict'
import { validateCctvUrl } from './cctvUrl.js'

test('validateCctvUrl accepts valid RTSP/HTTP LAN URLs and rejects unsafe schemes or loopback', () => {
  assert.equal(
    validateCctvUrl('rtsp://admin:pass123@192.168.1.100:554/Streaming/Channels/101'),
    'rtsp://admin:pass123@192.168.1.100:554/Streaming/Channels/101',
  )
  assert.equal(validateCctvUrl('rtsps://cam.warehouse.local/live'), 'rtsps://cam.warehouse.local/live')
  assert.equal(validateCctvUrl('http://10.0.0.50:8080/video'), 'http://10.0.0.50:8080/video')
  assert.equal(validateCctvUrl('https://cam.example.com/mjpeg'), 'https://cam.example.com/mjpeg')

  assert.equal(validateCctvUrl(''), '')
  assert.equal(validateCctvUrl('   '), '')
  assert.equal(validateCctvUrl('file:///C:/video.mp4'), '')
  assert.equal(validateCctvUrl('concat:a|b'), '')
  assert.equal(validateCctvUrl('rtsp://localhost:554/stream'), '')
  assert.equal(validateCctvUrl('rtsp://127.0.0.1:554/stream'), '')
  assert.equal(validateCctvUrl('http://169.254.1.10/stream'), '')
  assert.equal(validateCctvUrl('rtsp://[::1]:554/stream'), '')
  assert.equal(validateCctvUrl('rtsp://[::ffff:127.0.0.1]:554/stream'), '')
  assert.equal(validateCctvUrl('http://[::ffff:169.254.169.254]/latest'), '')
  assert.equal(validateCctvUrl('rtsp://[::ffff:0.0.0.0]:554/stream'), '')
  assert.equal(validateCctvUrl('rtsp://[::127.0.0.1]:554/stream'), '')
  assert.ok(validateCctvUrl('rtsp://[::ffff:192.168.1.100]:554/stream'))
  assert.equal(validateCctvUrl('rtsp://192.168.1.100:554/\n'), '')
})
