package app.watchit.mobile

import android.content.Context
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.os.Build
import java.io.File
import java.io.FileOutputStream
import java.security.MessageDigest

object WebAssets {
  private const val ASSET_ROOT = "web"
  private const val INDEX_FILE = "index.html"
  private const val STAMP_FILE = ".version"

  @JvmStatic
  fun extract(context: Context, targetDir: String) {
    val root = File(targetDir)
    val stamp = File(root, STAMP_FILE)
    val index = File(root, INDEX_FILE)
    val current = computeStamp(context)
    if (stamp.isFile && index.isFile && stamp.readText() == current) {
      return
    }
    if (root.exists()) {
      root.deleteRecursively()
    }
    root.mkdirs()
    copyAssetTree(context, ASSET_ROOT, root)
    stamp.writeText(current)
  }

  private fun computeStamp(context: Context): String {
    val packageStamp = packageUpdateStamp(context)
    if (packageStamp != null) {
      return packageStamp
    }
    return fallbackIndexStamp(context)
  }

  private fun packageUpdateStamp(context: Context): String? {
    val info = packageInfo(context) ?: return null
    if (info.lastUpdateTime <= 0L) {
      return null
    }
    return "${BuildConfig.VERSION_CODE}:${BuildConfig.VERSION_NAME}:${info.lastUpdateTime}"
  }

  @Suppress("DEPRECATION")
  private fun packageInfo(context: Context): PackageInfo? {
    return try {
      val manager = context.packageManager
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        manager.getPackageInfo(context.packageName, PackageManager.PackageInfoFlags.of(0))
      } else {
        manager.getPackageInfo(context.packageName, 0)
      }
    } catch (_: Exception) {
      null
    }
  }

  private fun fallbackIndexStamp(context: Context): String {
    val digest = MessageDigest.getInstance("SHA-256")
    digest.update("${BuildConfig.VERSION_CODE}:${BuildConfig.VERSION_NAME}:".toByteArray())
    try {
      context.assets.open("$ASSET_ROOT/$INDEX_FILE").use { input ->
        val buffer = ByteArray(4096)
        while (true) {
          val read = input.read(buffer)
          if (read <= 0) break
          digest.update(buffer, 0, read)
        }
      }
    } catch (_: Exception) {
    }
    return digest.digest().joinToString("") { "%02x".format(it) }
  }

  private fun copyAssetTree(context: Context, assetPath: String, target: File) {
    val assets = context.assets
    val children = assets.list(assetPath)
    if (children.isNullOrEmpty()) {
      target.parentFile?.mkdirs()
      assets.open(assetPath).use { input ->
        FileOutputStream(target).use { output ->
          input.copyTo(output)
        }
      }
      return
    }
    target.mkdirs()
    for (name in children) {
      copyAssetTree(context, "$assetPath/$name", File(target, name))
    }
  }
}
