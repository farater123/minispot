package com.minispot.app

import android.app.NotificationChannel
import android.app.NotificationManager
import android.os.Build
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import com.chaquo.python.Python
import com.chaquo.python.android.AndroidPlatform
import com.chaquo.python.android.PyApplication
import com.minispot.app.ai.AiClient
import com.minispot.app.bridge.PythonBridge
import com.minispot.app.data.AppDatabase
import com.minispot.app.data.LibraryRepository
import com.minispot.app.data.SecureStore
import com.minispot.app.data.SettingsStore
import com.minispot.app.player.PlaybackManager
import com.minispot.app.work.SyncWorker
import java.util.concurrent.TimeUnit

class MinispotApp : PyApplication() {
    lateinit var db: AppDatabase
        private set
    lateinit var settings: SettingsStore
        private set
    lateinit var secure: SecureStore
        private set
    lateinit var repository: LibraryRepository
        private set
    lateinit var ai: AiClient
        private set
    lateinit var playback: PlaybackManager
        private set

    override fun onCreate() {
        super.onCreate()
        instance = this
        db = AppDatabase.get(this)
        settings = SettingsStore(this)
        secure = SecureStore(this)
        repository = LibraryRepository(this, db)
        ai = AiClient()
        if (!Python.isStarted()) {
            Python.start(AndroidPlatform(this))
        }
        PythonBridge.configure(repository.pylibDir.absolutePath)
        playback = PlaybackManager(this)
        createChannels()
        scheduleSync()
    }

    private fun createChannels() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val manager = getSystemService(NotificationManager::class.java)
            manager.createNotificationChannel(
                NotificationChannel("playback", getString(R.string.channel_playback), NotificationManager.IMPORTANCE_LOW),
            )
            manager.createNotificationChannel(
                NotificationChannel("sync", getString(R.string.channel_sync), NotificationManager.IMPORTANCE_DEFAULT),
            )
        }
    }

    fun scheduleSync() {
        val constraints = Constraints.Builder()
            .setRequiredNetworkType(NetworkType.UNMETERED)
            .setRequiresBatteryNotLow(true)
            .build()
        val request = PeriodicWorkRequestBuilder<SyncWorker>(8, TimeUnit.HOURS)
            .setConstraints(constraints)
            .build()
        WorkManager.getInstance(this).enqueueUniquePeriodicWork("minispot-sync", ExistingPeriodicWorkPolicy.KEEP, request)
    }

    companion object {
        lateinit var instance: MinispotApp
            private set
    }
}
