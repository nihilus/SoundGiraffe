package com.soundgiraffe.app.data

import java.util.Locale

/** Groups likely duplicate tracks by metadata and by audio/duration fingerprint. */
object DuplicateFinder {
    fun findDuplicates(tracks: List<Track>): List<List<String>> {
        val parent = IntArray(tracks.size) { it }
        val rank = IntArray(tracks.size)

        fun find(index: Int): Int {
            var root = index
            while (parent[root] != root) root = parent[root]
            var node = index
            while (parent[node] != node) {
                val next = parent[node]
                parent[node] = root
                node = next
            }
            return root
        }

        fun union(a: Int, b: Int) {
            var rootA = find(a)
            var rootB = find(b)
            if (rootA == rootB) return
            if (rank[rootA] < rank[rootB]) {
                val tmp = rootA
                rootA = rootB
                rootB = tmp
            }
            parent[rootB] = rootA
            if (rank[rootA] == rank[rootB]) rank[rootA]++
        }

        val byMetadata = HashMap<String, MutableList<Int>>()
        val byFingerprint = HashMap<Pair<Long, Int>, MutableList<Int>>()
        tracks.forEachIndexed { index, track ->
            val artist = normalise(track.artist)
            val title = normalise(track.title)
            if (artist.isNotEmpty() && title.isNotEmpty()) {
                byMetadata.getOrPut("$artist\u0000$title") { mutableListOf() } += index
            }
            if (track.durationMs > 0 && track.path.isNotEmpty()) {
                byFingerprint.getOrPut(track.durationMs to track.path.length) { mutableListOf() } += index
            }
        }

        for (group in byMetadata.values + byFingerprint.values) {
            if (group.size < 2) continue
            for (i in 1 until group.size) union(group[0], group[i])
        }

        val groups = LinkedHashMap<Int, MutableList<String>>()
        tracks.forEachIndexed { index, track ->
            groups.getOrPut(find(index)) { mutableListOf() } += track.id
        }
        return groups.values.filter { it.size >= 2 }
    }

    private fun normalise(value: String): String = buildString(value.length) {
        var pendingSpace = false
        for (c in value.lowercase(Locale.ROOT)) {
            if (c.isLetterOrDigit()) {
                if (pendingSpace && isNotEmpty()) append(' ')
                append(c)
                pendingSpace = false
            } else {
                pendingSpace = true
            }
        }
    }
}
