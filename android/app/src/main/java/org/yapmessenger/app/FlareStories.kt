package org.yapmessenger.app

/*
 * Flare stories: how the flares on this phone are grouped into the circles at the top of Chats, and which flare the full-screen
 * viewer shows next. Plain Kotlin, so that it can be tested without a screen.
 */

internal const val OwnStoryKey = "own"
internal const val NearbyStoryKey = "nearby"
internal fun friendStoryKey(contactId: String) = "friend:$contactId"

/** One circle's flares, oldest first, which is the order they are watched in. */
internal data class FlareGroup(val key: String, val posts: List<FlarePost>) {
    /** The friend's contact id (friends' groups only). */
    val posterId get() = key.removePrefix("friend:")
    val newest get() = posts.maxOf { it.arrivedAt }
}

/** The circles: your own, one for everyone nearby, then one for each friend. */
internal data class FlareStories(
    val own: FlareGroup?,
    val nearby: FlareGroup?,
    /** Friends with something new first, then the rest; newest first within each. */
    val friends: List<FlareGroup>,
    /** The ids of the flares not yet looked at. Your own are never counted. */
    val unseen: Set<String>
) {
    fun group(key: String): FlareGroup? = when (key) {
        OwnStoryKey -> own
        NearbyStoryKey -> nearby
        else -> friends.firstOrNull { it.key == key }
    }

    /** The other people's circles in the order they appear in the row. */
    fun inRowOrder(): List<FlareGroup> = listOfNotNull(nearby) + friends

    fun unseenIn(group: FlareGroup) = group.posts.count { it.id in unseen }
}

/** Sorts what Flare shows ([posts]) and your own flares ([own]) into circles. */
internal fun flareStories(posts: List<FlarePost>, own: List<FlarePost>, seen: (String) -> Boolean): FlareStories {
    val unseen = posts.filter { !seen(it.id) }.map { it.id }.toSet()
    fun group(key: String, of: List<FlarePost>) = if (of.isEmpty()) null else FlareGroup(key, of.sortedWith(compareBy({ it.arrivedAt }, { it.id })))
    val friends = posts.filter { it.source == FlareSource.Friend }.groupBy { it.posterId }
        .mapNotNull { (id, theirs) -> group(friendStoryKey(id), theirs) }
        .sortedWith(compareByDescending<FlareGroup> { g -> g.posts.any { it.id in unseen } }.thenByDescending { it.newest }.thenBy { it.key })
    return FlareStories(group(OwnStoryKey, own), group(NearbyStoryKey, posts.filter { it.source == FlareSource.Nearby }), friends, unseen)
}

private fun flares(count: Int) = if (count == 1) "flare" else "flares"

/** What a screen reader says for a friend's circle, so that the ring's colour is not the only sign of something new. */
internal fun friendStoryDescription(name: String, unseen: Int) =
    if (unseen > 0) "$name, $unseen new ${flares(unseen)}" else "$name, flares, all seen"

internal fun nearbyStoryDescription(total: Int, unseen: Int) =
    if (unseen > 0) "Nearby, $total ${flares(total)}, $unseen new" else "Nearby, $total ${flares(total)}, all seen"

/**
 * Where the viewer is. [queue] holds the circles it will play, fixed when it was opened; [order] is the current circle's flare ids
 * as last seen, so that the viewer can carry on from the right place when a flare goes while it is on screen.
 */
internal data class FlareViewing(
    val queue: List<String>,
    val group: Int,
    val id: String,
    val order: List<String>,
    /** Raised to play the current flare again from the start. */
    val run: Int = 0
) {
    val key get() = queue[group]
}

internal object FlareSequence {
    private fun ids(stories: FlareStories, key: String) = stories.group(key)?.posts?.map { it.id }.orEmpty()

    /** The first circle from [from] that still has flares, at its first unseen one. Null when there is none: the viewer closes. */
    private fun enter(queue: List<String>, from: Int, stories: FlareStories): FlareViewing? {
        for (at in from until queue.size) {
            val order = ids(stories, queue[at])
            if (order.isEmpty()) continue
            return FlareViewing(queue, at, order.firstOrNull { it in stories.unseen } ?: order.first(), order)
        }
        return null
    }

    /**
     * Opening a circle. Opened on one with something new, the viewer goes on to the circles after it that also had something new at
     * that moment; otherwise it plays that circle and closes.
     */
    fun open(stories: FlareStories, key: String): FlareViewing? {
        val group = stories.group(key) ?: return null
        val queue = if (stories.unseenIn(group) == 0) listOf(key)
        else listOf(key) + stories.inRowOrder().dropWhile { it.key != key }.drop(1).filter { stories.unseenIn(it) > 0 }.map { it.key }
        return enter(queue, 0, stories)
    }

    /** Opening from a notification: the friends with something new, if there still are any. */
    fun openUnseenFriends(stories: FlareStories): FlareViewing? =
        enter(stories.friends.filter { stories.unseenIn(it) > 0 }.map { it.key }, 0, stories)

    /**
     * Brings [at] up to date: flares that have arrived join the circle, and if the one on screen has gone (expired, deleted or
     * hidden) the viewer moves to the next one, or returns null when nothing is left to show.
     */
    fun reconcile(at: FlareViewing, stories: FlareStories): FlareViewing? {
        val live = ids(stories, at.key)
        if (at.id in live) return if (live == at.order) at else at.copy(order = live)
        val after = at.order.drop(at.order.indexOf(at.id) + 1).firstOrNull { it in live } ?: live.firstOrNull { it !in at.order }
        return if (after != null) at.copy(id = after, order = live) else enter(at.queue, at.group + 1, stories)
    }

    fun next(at: FlareViewing, stories: FlareStories): FlareViewing? {
        val now = reconcile(at, stories) ?: return null
        if (now.id != at.id) return now
        val i = now.order.indexOf(now.id)
        return if (i + 1 < now.order.size) now.copy(id = now.order[i + 1]) else enter(now.queue, now.group + 1, stories)
    }

    /** One back: within the circle, then to the end of the one before. At the very start the flare plays again. */
    fun previous(at: FlareViewing, stories: FlareStories): FlareViewing? {
        val now = reconcile(at, stories) ?: return null
        if (now.id != at.id) return now
        val i = now.order.indexOf(now.id)
        if (i > 0) return now.copy(id = now.order[i - 1])
        for (earlier in now.group - 1 downTo 0) {
            val order = ids(stories, now.queue[earlier])
            if (order.isNotEmpty()) return FlareViewing(now.queue, earlier, order.last(), order)
        }
        return now.copy(run = now.run + 1)
    }
}
