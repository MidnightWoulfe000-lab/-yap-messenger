package org.yapmessenger.app

import android.content.Context

/*
 * The "Enhanced security" master switch. It stores no state of its own: it is on when every option that is available on this
 * phone is in its more private position. The only thing remembered is which options the master itself changed, so that turning
 * it off can put those back.
 */

/** The options under Enhanced security. "On" below always means the more private position. */
internal enum class SecurityOption(val label: String) {
    AppLock("App lock"),
    HideNames("Hide my real name in groups"),
    /** The more private position is "Show message text in notifications" OFF, which is also the app's default. */
    HideText("Hidden message text"),
    DirectTor("Direct through Tor"),
    FlareOff("Turn Flare off")
}

/** Where every option stands now. An option that is not in [available] is left out of the count and never changed. */
internal data class SecurityState(val on: Set<SecurityOption>, val available: Set<SecurityOption>)

internal object EnhancedSecurityRules {
    /** The options whose more private position is what Yap does by default. */
    private val onByDefault = setOf(SecurityOption.HideText)

    fun count(state: SecurityState) = state.available.count { it in state.on }
    fun masterOn(state: SecurityState) = state.available.isNotEmpty() && count(state) == state.available.size

    /** The options the master has to change to be on. */
    fun toTurnOn(state: SecurityState): Set<SecurityOption> = state.available - state.on

    /** What is remembered after the master was turned on. Options it changed on an earlier press stay remembered. */
    fun rememberedAfterTurnOn(state: SecurityState, remembered: Set<SecurityOption>) = remembered + toTurnOn(state)

    /**
     * The options to move back to the less private position when the master is turned off: the ones the master changed. An option
     * changed by hand since is no longer remembered, so it keeps the value it was given. With nothing to put back (every option
     * was set one by one) each option returns to the app's default.
     */
    fun toTurnOff(state: SecurityState, remembered: Set<SecurityOption>): Set<SecurityOption> {
        val current = state.available.intersect(state.on)
        return current.intersect(remembered).ifEmpty { current - onByDefault }
    }
}

/** What the master changed, kept on this phone. */
internal class EnhancedSecurityMemory(private val load: () -> Set<String>, private val save: (Set<String>) -> Unit) {
    fun remembered(): Set<SecurityOption> = load().mapNotNull { name -> SecurityOption.entries.firstOrNull { it.name == name } }.toSet()
    fun remember(options: Set<SecurityOption>) = save(options.map { it.name }.toSet())
    /** The person set this option themselves, so turning the master off leaves it alone. */
    fun changedByHand(option: SecurityOption) { val now = remembered(); if (option in now) remember(now - option) }
    fun clear() = remember(emptySet())

    companion object {
        fun on(context: Context): EnhancedSecurityMemory {
            val prefs = context.applicationContext.getSharedPreferences("enhanced-security", Context.MODE_PRIVATE)
            return EnhancedSecurityMemory({ prefs.getStringSet("changed_by_master", null).orEmpty().toSet() }) {
                prefs.edit().putStringSet("changed_by_master", it).apply()
            }
        }
        /** Nothing is kept: for previews and tests. */
        fun inMemory(): EnhancedSecurityMemory { var kept = emptySet<String>(); return EnhancedSecurityMemory({ kept }) { kept = it } }
    }
}
