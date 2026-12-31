package org.yapmessenger.app

/** A friend a friends flare can go to now. */
internal data class FlareFriend(val id: String, val name: String, val photo: androidx.compose.ui.graphics.ImageBitmap? = null)

/** The engine's answer when a chosen friend can no longer be sent to. The post is kept so that the person can choose again. */
internal const val FlareFriendGone = "One of the friends you chose is no longer available. Choose again."

/**
 * Who a friends flare can go to now: paired contacts that are ready, under their own contact id (not the "secure:" chat key).
 * Retired and blocked contacts are not in the list the app is given, and groups are never in it.
 */
internal fun flareFriends(contacts: List<SecureContact>, photo: (String) -> androidx.compose.ui.graphics.ImageBitmap? = { null }) =
    contacts.filter { it.ready }.map { FlareFriend(it.id, it.name, photo(it.id)) }

internal enum class FriendsTick { None, Some, All }

/** How many friends the footer names before it counts the rest. */
private const val NamedInSummary = 2

/**
 * Who a flare is for. Nothing is ticked to start with, and nothing is remembered from the flare before.
 *
 * "Everyone" is kept apart from "every friend happens to be ticked": only the person can choose it, so a partial choice never
 * turns into all friends when the list changes underneath it.
 */
internal data class FlareAudience(val public: Boolean = false, val ticked: Set<String> = emptySet(), private val everyone: Boolean = false) {
    private fun tickedNow(friends: List<FlareFriend>) = friends.filter { it.id in ticked }

    fun tick(friends: List<FlareFriend>): FriendsTick {
        val count = tickedNow(friends).size
        return if (count == 0) FriendsTick.None else if (count == friends.size) FriendsTick.All else FriendsTick.Some
    }

    fun togglePublic() = copy(public = !public)

    /** Drops the ticks of friends who are no longer there, so that one who comes back is not ticked again. */
    fun keeping(friends: List<FlareFriend>): FlareAudience {
        val left = tickedNow(friends).mapTo(HashSet()) { it.id }
        return if (left.size == ticked.size) this else copy(ticked = left, everyone = everyone && left.isNotEmpty())
    }

    /** "Your friends": ticks every friend, or unticks them all if they were all ticked. */
    fun toggleAll(friends: List<FlareFriend>) =
        if (tick(friends) == FriendsTick.All) copy(ticked = emptySet(), everyone = false)
        else copy(ticked = friends.mapTo(HashSet()) { it.id }, everyone = true)

    fun toggle(id: String, friends: List<FlareFriend>): FlareAudience {
        if (id in ticked) return copy(ticked = ticked - id, everyone = false)
        val next = ticked + id
        return copy(ticked = next, everyone = friends.all { it.id in next })
    }

    fun chosenCount(friends: List<FlareFriend>) = tickedNow(friends).size

    fun any(friends: List<FlareFriend>) = public || tickedNow(friends).isNotEmpty()

    fun modes(friends: List<FlareFriend>) = FlareModes(public, tickedNow(friends).isNotEmpty())

    /**
     * The list for the friends route: null means all friends, and is sent only when the person chose them all and they are all
     * still ticked. Otherwise exactly the ids ticked that are still friends.
     */
    fun recipients(friends: List<FlareFriend>): List<String>? =
        if (everyone && tick(friends) == FriendsTick.All) null else tickedNow(friends).map { it.id }

    /** The footer's words. */
    fun summary(friends: List<FlareFriend>): String {
        val names = sorted(tickedNow(friends)).map { it.name }
        val who = when {
            names.isEmpty() -> null
            recipients(friends) == null -> if (public) "all friends" else "All friends"
            names.size == 1 -> names[0]
            names.size == NamedInSummary -> "${names[0]} and ${names[1]}"
            else -> names.take(NamedInSummary).joinToString(", ") + " and ${names.size - NamedInSummary} " +
                if (names.size - NamedInSummary == 1) "other" else "others"
        }
        return when {
            public -> if (who == null) "Public" else "Public, $who"
            else -> who ?: "Choose who gets it"
        }
    }

    companion object {
        fun sorted(friends: List<FlareFriend>) = friends.sortedWith(compareBy({ it.name.lowercase() }, { it.id }))

        /** The friends shown while searching, by the same matching as Forward. */
        fun matching(friends: List<FlareFriend>, query: String) =
            sorted(if (query.isBlank()) friends else friends.filter { nameMatches(it.name, query) })
    }
}
