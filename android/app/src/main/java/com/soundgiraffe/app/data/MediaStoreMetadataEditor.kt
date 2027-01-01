package com.soundgiraffe.app.data

import android.content.ContentValues
import android.content.Context
import android.media.MediaScannerConnection
import android.net.Uri
import android.os.Build
import android.provider.MediaStore

object MediaStoreMetadataEditor {
    data class UpdateResult(val updated: Boolean, val error: String? = null)

    fun updateMetadata(context: Context, uri: Uri, tags: EditableTags): UpdateResult {
        return try {
            val values = ContentValues()
            tags.title?.let { values.put(MediaStore.Audio.Media.TITLE, it) }
            tags.artist?.let { values.put(MediaStore.Audio.Media.ARTIST, it) }
            tags.album?.let { values.put(MediaStore.Audio.Media.ALBUM, it) }
            tags.genre?.let { values.put(MediaStore.Audio.Media.GENRE, it) }
            tags.year?.let { values.put(MediaStore.Audio.Media.YEAR, it) }
            tags.track?.let { values.put(MediaStore.Audio.Media.TRACK, it) }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                tags.albumArtist?.let { values.put(MediaStore.Audio.Media.ALBUM_ARTIST, it) }
                tags.disc?.let { values.put(MediaStore.Audio.Media.DISC_NUMBER, it) }
            }
            if (values.size() == 0) return UpdateResult(true)
            val rows = context.contentResolver.update(uri, values, null, null)
            if (rows > 0) {
                UpdateResult(true)
            } else {
                UpdateResult(false, "No matching MediaStore entry for $uri")
            }
        } catch (e: SecurityException) {
            UpdateResult(false, e.message ?: "Permission denied updating $uri")
        } catch (e: IllegalArgumentException) {
            UpdateResult(false, e.message ?: "Invalid MediaStore update for $uri")
        } catch (e: Exception) {
            UpdateResult(false, e.message ?: e.javaClass.simpleName)
        }
    }

    fun writeId3(context: Context, path: String, tags: EditableTags): UpdateResult {
        val write = Id3TagEditor.writeTagsToFile(path, tags)
        if (write.isFailure) {
            val cause = write.exceptionOrNull()
            return UpdateResult(false, cause?.message ?: "Failed to write ID3 tag")
        }
        return try {
            MediaScannerConnection.scanFile(context, arrayOf(path), null) { _, _ -> }
            UpdateResult(true)
        } catch (e: SecurityException) {
            UpdateResult(false, "Tag written; media scan permission denied: ${e.message ?: path}")
        } catch (e: Exception) {
            UpdateResult(false, "Tag written; media scan failed: ${e.message ?: e.javaClass.simpleName}")
        }
    }
}
