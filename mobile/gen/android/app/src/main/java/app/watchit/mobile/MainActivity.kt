package app.watchit.mobile

import android.content.res.Configuration
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.webkit.WebView
import android.widget.FrameLayout
import androidx.activity.enableEdgeToEdge
import androidx.media3.ui.PlayerView

class MainActivity : TauriActivity() {
  private var playerView: PlayerView? = null

  companion object {
    @Volatile
    var current: MainActivity? = null
      private set
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    current = this
  }

  override fun onPause() {
    super.onPause()
    val inPip = Build.VERSION.SDK_INT >= Build.VERSION_CODES.N && isInPictureInPictureMode
    if (!inPip) {
      NativePlayerController.onActivityPause()
    }
  }

  override fun onUserLeaveHint() {
    super.onUserLeaveHint()
    if (NativePlayerController.isPlaying()) {
      NativePlayerController.enterPip()
    }
  }

  override fun onPictureInPictureModeChanged(
    isInPictureInPictureMode: Boolean,
    newConfig: Configuration
  ) {
    super.onPictureInPictureModeChanged(isInPictureInPictureMode, newConfig)
    findWebView()?.visibility = if (isInPictureInPictureMode) View.GONE else View.VISIBLE
  }

  override fun onDestroy() {
    NetworkMonitor.stop()
    NativePlayerController.release()
    playerView = null
    if (current === this) {
      current = null
    }
    super.onDestroy()
  }

  fun ensurePlayerView(): PlayerView {
    playerView?.let { return it }
    val root = findViewById<FrameLayout>(android.R.id.content)
    val view = PlayerView(this).apply {
      useController = false
      setBackgroundColor(Color.BLACK)
      visibility = View.GONE
      layoutParams = FrameLayout.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.MATCH_PARENT
      )
    }
    root.addView(view, 0)
    playerView = view
    return view
  }

  fun setVideoLayerActive(active: Boolean) {
    val view = playerView ?: if (active) ensurePlayerView() else null
    view?.visibility = if (active) View.VISIBLE else View.GONE
    findWebView()?.setBackgroundColor(if (active) Color.TRANSPARENT else Color.BLACK)
    if (active) {
      window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    } else {
      window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }
  }

  private fun findWebView(): WebView? {
    val root = findViewById<ViewGroup>(android.R.id.content) ?: return null
    return findWebViewIn(root)
  }

  private fun findWebViewIn(group: ViewGroup): WebView? {
    for (i in 0 until group.childCount) {
      val child = group.getChildAt(i)
      if (child is WebView) return child
      if (child is ViewGroup) {
        val found = findWebViewIn(child)
        if (found != null) return found
      }
    }
    return null
  }
}
