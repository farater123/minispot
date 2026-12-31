package com.minispot.app.work

import android.content.Context
import androidx.work.CoroutineWorker
import androidx.work.WorkerParameters
import com.minispot.app.MinispotApp
import com.minispot.app.bridge.PythonBridge
import com.minispot.app.data.toModel
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext

class SyncWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        val app = applicationContext as? MinispotApp ?: return Result.failure()
        val settings = app.settings.current()
        // 1. Telegram sync (if logged in and channels are selected).
        if (settings.tgApiId > 0 && app.secure.tgApiHash.isNotBlank() && settings.tgChannels.isNotEmpty()) {
            val sessionDir = app.repository.tgDir.absolutePath
            val auth = PythonBridge.tgIsAuthorized(settings.tgApiId, app.secure.tgApiHash, sessionDir)
            if (auth.ok && auth.value == true) {
                val res = PythonBridge.tgSync(
                    settings.tgApiId,
                    app.secure.tgApiHash,
                    settings.tgPhone,
                    sessionDir,
                    settings.tgChannels,
                    app.repository.libraryDir.absolutePath,
                    200,
                )
                if (res.ok) app.repository.refreshLibraryFromDisk()
            }
        }
        // 2. yt-dlp auto-update check (at most once per 3 days).
        if (settings.autoUpdateYtdlp) {
            val now = System.currentTimeMillis() / 1000
            if (now - settings.lastYtdlpUpdateCheck > 3 * 24 * 3600) {
                withContext(Dispatchers.IO) {
                    val res = PythonBridge.ytdlpUpdate(app.repository.pylibDir.absolutePath)
                    if (res.ok) app.settings.update { it.copy(lastYtdlpUpdateCheck = now) }
                }
            }
        }
        // 3. Refresh recommendation cache when stale.
        val (_, generatedAt) = app.repository.loadCachedShelves()
        val ttl = settings.recsRefreshHours.coerceIn(1, 24) * 3600L
        if (System.currentTimeMillis() / 1000 - generatedAt > ttl) {
            val tracks = app.repository.tracksFlowSnapshot()
            app.repository.refreshRecommendations(settings, tracks.firstOrNull())
        }
        return Result.success()
    }
}

private suspend fun com.minispot.app.data.LibraryRepository.tracksFlowSnapshot(): List<com.minispot.app.data.Track> =
    tracksFlow.first().map { it.toModel() }
