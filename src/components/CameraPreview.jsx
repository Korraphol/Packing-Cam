export default function CameraPreview({ videoRef, previewUrl = '', ready, error }) {
  return (
    <div className="camera-frame">
      {previewUrl ? (
        <img src={previewUrl} alt="กล้องแพ็กสินค้า" className="camera-video" />
      ) : (
        <video ref={videoRef} className="camera-video" playsInline muted />
      )}
      {!ready && !error && <div className="camera-overlay">กำลังเปิดกล้อง...</div>}
      {!ready && error && <div className="camera-overlay camera-overlay-error">{error}</div>}
    </div>
  )
}
