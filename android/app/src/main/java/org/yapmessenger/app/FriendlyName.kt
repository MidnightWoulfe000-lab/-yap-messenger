package org.yapmessenger.app

import java.security.SecureRandom

/**
 * A random friendly name such as "Blue Fox", for "Your name in this group" while real names are
 * hidden. Made on the phone from two short lists; nothing is sent to anyone to make it.
 */
internal object FriendlyName {
    private val first = listOf("Blue", "Red", "Green", "Golden", "Silver", "Quiet", "Brave", "Swift", "Calm", "Bright", "Amber", "Misty", "Sunny", "Bold", "Gentle", "Lucky")
    private val second = listOf("Fox", "Owl", "Otter", "Heron", "Badger", "Falcon", "Hare", "Robin", "Lynx", "Wren", "Seal", "Finch", "Stoat", "Crane", "Newt", "Swan")
    private val random = SecureRandom()

    fun make(): String = "${first[random.nextInt(first.size)]} ${second[random.nextInt(second.size)]}"
}
