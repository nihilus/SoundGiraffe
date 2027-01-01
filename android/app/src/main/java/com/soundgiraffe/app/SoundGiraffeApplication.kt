package com.soundgiraffe.app

import android.app.Application
import com.soundgiraffe.app.data.LibraryRepository

class SoundGiraffeApplication : Application() {
    val repository: LibraryRepository by lazy { LibraryRepository(this) }

    override fun onCreate() {
        super.onCreate()
        repository
    }
}
