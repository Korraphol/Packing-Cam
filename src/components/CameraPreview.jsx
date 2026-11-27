export default function CameraPreview({ previewUrl = '', ready, error }) {
  return (
    <div className="camera-frame">
      {previewUrl ? (
        <img src={previewUrl} alt="กล้องแพ็กสินค้า" className="camera-video" />
      ) : (
        <div className="camera-video" aria-label="กำลังรอภาพจากกล้อง" />
      )}
      {!ready && !error && <div className="camera-overlay">กำลังเปิดกล้อง...</div>}
      {!ready && error && <div className="camera-overlay camera-overlay-error">{error}</div>}
    </div>
  )
}
