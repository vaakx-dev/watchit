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
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.media3.ui.PlayerView

class MainActivity : TauriActivity() {
  private var playerView: PlayerView? = null
  private var videoLayerActive = false

  companion object {
    @Volatile
    var current: MainActivity? = null
      private set
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge(
      statusBarStyle = SystemBarStyle.dark(Color.BLACK),
      navigationBarStyle = SystemBarStyle.dark(Color.BLACK)
    )
    super.onCreate(savedInstanceState)
    current = this
    applyDarkSystemBars()
    installWindowInsets()
  }

  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    requestInsetsUpdate()
  }

  override fun onWindowFocusChanged(hasFocus: Boolean) {
    super.onWindowFocusChanged(hasFocus)
    if (hasFocus && videoLayerActive) {
      hideSystemBars()
    }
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
    videoLayerActive = false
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
    videoLayerActive = active
    val view = playerView ?: if (active) ensurePlayerView() else null
    view?.visibility = if (active) View.VISIBLE else View.GONE
    findWebView()?.setBackgroundColor(if (active) Color.TRANSPARENT else Color.BLACK)
    if (active) {
      window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
      hideSystemBars()
    } else {
      window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
      showSystemBars()
    }
    requestInsetsUpdate()
  }

  private fun installWindowInsets() {
    val root = findViewById<View>(android.R.id.content) ?: return
    root.setBackgroundColor(Color.BLACK)
    ViewCompat.setOnApplyWindowInsetsListener(root) { view, insets ->
      if (videoLayerActive) {
        view.setPadding(0, 0, 0, 0)
        insets
      } else {
        val types = WindowInsetsCompat.Type.systemBars() or
          WindowInsetsCompat.Type.displayCutout() or
          WindowInsetsCompat.Type.ime()
        val bars = insets.getInsets(types)
        view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
        WindowInsetsCompat.CONSUMED
      }
    }
    ViewCompat.requestApplyInsets(root)
  }

  private fun requestInsetsUpdate() {
    val root = findViewById<View>(android.R.id.content) ?: return
    if (videoLayerActive) {
      root.setPadding(0, 0, 0, 0)
    }
    ViewCompat.requestApplyInsets(root)
  }

  private fun applyDarkSystemBars() {
    val controller = WindowInsetsControllerCompat(window, window.decorView)
    controller.isAppearanceLightStatusBars = false
    controller.isAppearanceLightNavigationBars = false
  }

  private fun hideSystemBars() {
    val controller = WindowInsetsControllerCompat(window, window.decorView)
    controller.systemBarsBehavior =
      WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
    controller.hide(WindowInsetsCompat.Type.systemBars())
  }

  private fun showSystemBars() {
    val controller = WindowInsetsControllerCompat(window, window.decorView)
    controller.show(WindowInsetsCompat.Type.systemBars())
    controller.isAppearanceLightStatusBars = false
    controller.isAppearanceLightNavigationBars = false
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
