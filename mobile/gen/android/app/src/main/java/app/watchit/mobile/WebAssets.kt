package app.watchit.mobile

import android.content.Context
import java.io.File
import java.io.FileOutputStream
import java.security.MessageDigest

object WebAssets {
  private const val ASSET_ROOT = "web"
  private const val STAMP_FILE = ".version"

  @JvmStatic
  fun extract(context: Context, targetDir: String) {
    val root = File(targetDir)
    val stamp = File(root, STAMP_FILE)
    val current = computeStamp(context)
    if (stamp.exists() && stamp.readText() == current) {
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
    val digest = MessageDigest.getInstance("SHA-256")
    digest.update("${BuildConfig.VERSION_CODE}:${BuildConfig.VERSION_NAME}:".toByteArray())
    val paths = ArrayList<String>()
    collectAssetPaths(context, ASSET_ROOT, paths)
    paths.sort()
    for (path in paths) {
      digest.update(path.toByteArray())
      digest.update(0.toByte())
    }
    try {
      context.assets.open("$ASSET_ROOT/index.html").use { input ->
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

  private fun collectAssetPaths(context: Context, assetPath: String, out: MutableList<String>) {
    val children = context.assets.list(assetPath)
    if (children.isNullOrEmpty()) {
      out.add(assetPath)
      return
    }
    for (name in children) {
      collectAssetPaths(context, "$assetPath/$name", out)
    }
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
