package app.watchit.mobile

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Handler
import android.os.Looper
import org.json.JSONObject
import java.util.concurrent.ConcurrentHashMap

object NetworkMonitor {
  private const val DEBOUNCE_MS = 300L

  private val mainHandler = Handler(Looper.getMainLooper())
  private val networks = ConcurrentHashMap<Network, NetworkCapabilities>()
  private var manager: ConnectivityManager? = null
  private var callback: ConnectivityManager.NetworkCallback? = null
  private var wasConnected = false

  @JvmStatic
  private external fun onNetworkChanged(stateJson: String)

  private val emitRunnable = Runnable {
    val state = collectState()
    if (state.connected) {
      NativePlayerController.onNetworkRestored()
    }
    wasConnected = state.connected
    try {
      onNetworkChanged(state.toJson())
    } catch (_: UnsatisfiedLinkError) {
    }
  }

  @JvmStatic
  fun start(context: Context) {
    val appContext = context.applicationContext
    mainHandler.post {
      stopInternal()
      val cm = appContext.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
        ?: return@post
      seedActiveNetwork(cm)
      val cb = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) {
          cm.getNetworkCapabilities(network)?.let { networks[network] = it }
          scheduleEmit()
        }

        override fun onLost(network: Network) {
          networks.remove(network)
          scheduleEmit()
        }

        override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
          networks[network] = caps
          scheduleEmit()
        }
      }
      val request = NetworkRequest.Builder()
        .removeCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
        .build()
      cm.registerNetworkCallback(request, cb)
      manager = cm
      callback = cb
      scheduleEmit()
    }
  }

  @JvmStatic
  fun stop() {
    mainHandler.post { stopInternal() }
  }

  private fun seedActiveNetwork(cm: ConnectivityManager) {
    val active = cm.activeNetwork ?: return
    val caps = cm.getNetworkCapabilities(active) ?: return
    networks[active] = caps
    wasConnected = caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
  }

  private fun stopInternal() {
    mainHandler.removeCallbacks(emitRunnable)
    val cm = manager
    val cb = callback
    if (cm != null && cb != null) {
      try {
        cm.unregisterNetworkCallback(cb)
      } catch (_: IllegalArgumentException) {
      }
    }
    networks.clear()
    manager = null
    callback = null
    wasConnected = false
  }

  private fun scheduleEmit() {
    mainHandler.removeCallbacks(emitRunnable)
    mainHandler.postDelayed(emitRunnable, DEBOUNCE_MS)
  }

  private fun collectState(): Snapshot {
    var connected = false
    var wifi = false
    var cellular = false
    var vpn = false
    for (caps in networks.values) {
      if (caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)) {
        connected = true
      }
      if (caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) {
        wifi = true
      }
      if (caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)) {
        cellular = true
      }
      if (caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) {
        vpn = true
      }
    }
    return Snapshot(connected, wifi, cellular, vpn)
  }

  private data class Snapshot(
    val connected: Boolean,
    val wifi: Boolean,
    val cellular: Boolean,
    val vpn: Boolean,
  ) {
    fun toJson(): String {
      val json = JSONObject()
      json.put("connected", connected)
      json.put("wifi", wifi)
      json.put("cellular", cellular)
      json.put("vpn", vpn)
      return json.toString()
    }
  }
}
