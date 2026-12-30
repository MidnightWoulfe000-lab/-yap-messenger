package org.yapmessenger.app

import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

/**
 * The bounded worker of flare engine specification section 3, used for inspecting received media and for making pictures of it.
 * A platform media call cannot be interrupted, so a call that passes its deadline is given up on: the request fails, the thread
 * is never used again, and a replacement is started. At [MAX_WEDGED] stuck threads it stops altogether, answers everything
 * waiting with [Outcome.Paused], and resumes when a stuck call returns. So there are never more than three of its threads.
 */
internal class FlareWorker(
    private val name: String,
    private val capacity: Int,
    private val deadlineMs: Long,
    private val onPaused: (Boolean) -> Unit = {}
) {
    sealed class Outcome<out T> {
        class Done<T>(val value: T) : Outcome<T>()
        object Failed : Outcome<Nothing>()
        /** Not run: the worker is paused or its queue is full. */
        object Paused : Outcome<Nothing>()
    }

    private class Job(val run: ((() -> Unit) -> Unit) -> Any?, val done: (Outcome<Any?>) -> Unit) {
        val settled = AtomicBoolean(false)
        @Volatile var abort: (() -> Unit)? = null
    }

    private val lock = Object()
    private val queue = ArrayDeque<Job>()
    private val timer = Executors.newSingleThreadScheduledExecutor { Thread(it, "$name-timer").apply { isDaemon = true } }
    private var live: Thread? = null
    private var wedged = 0
    private var closed = false

    val isPaused get() = synchronized(lock) { wedged >= MAX_WEDGED }
    /** Calls given up on that have not returned. */
    val stuck get() = synchronized(lock) { wedged }

    /**
     * Queues [work]. It is given a way to register how to abort it (releasing a retriever, say). [done] is called exactly once,
     * on a worker or timer thread.
     */
    @Suppress("UNCHECKED_CAST")
    fun <T> submit(work: (onAbort: (() -> Unit) -> Unit) -> T, done: (Outcome<T>) -> Unit) {
        val job = Job(work, done as (Outcome<Any?>) -> Unit)
        val accepted = synchronized(lock) {
            if (closed || wedged >= MAX_WEDGED || queue.size >= capacity) false
            else { queue.addLast(job); startIfNeeded(); lock.notifyAll(); true }
        }
        if (!accepted) job.done(Outcome.Paused)
    }

    private fun startIfNeeded() {
        if (live == null && wedged < MAX_WEDGED && !closed) live = Thread({ loop() }, name).apply { isDaemon = true; start() }
    }

    private fun loop() {
        while (true) {
            val job = synchronized(lock) {
                while (queue.isEmpty() && !closed) lock.wait()
                if (closed) return
                queue.removeFirst()
            }
            // The deadline starts when the request is taken, not when it was queued.
            val self = Thread.currentThread()
            val deadline = timer.schedule({ expire(job, self) }, deadlineMs, TimeUnit.MILLISECONDS)
            val outcome: Outcome<Any?> = try { Outcome.Done(job.run { job.abort = it }) } catch (_: Exception) { Outcome.Failed } catch (_: OutOfMemoryError) { Outcome.Failed }
            if (job.settled.compareAndSet(false, true)) { deadline.cancel(false); job.done(outcome) }
            else { returned(); return } // a stuck thread that came back is never reused
        }
    }

    private fun expire(job: Job, thread: Thread) {
        if (!job.settled.compareAndSet(false, true)) return
        val waiting = ArrayList<Job>()
        val nowPaused = synchronized(lock) {
            if (live === thread) live = null
            wedged++
            if (wedged >= MAX_WEDGED) { waiting.addAll(queue); queue.clear(); true } else { startIfNeeded(); false }
        }
        // Best effort, and on its own thread because releasing a stuck decoder can itself block.
        job.abort?.let { abort -> Thread({ runCatching(abort) }, "$name-abort").apply { isDaemon = true; start() } }
        job.done(Outcome.Failed)
        if (nowPaused) { onPaused(true); waiting.forEach { if (it.settled.compareAndSet(false, true)) it.done(Outcome.Paused) } }
    }

    private fun returned() {
        val resumed = synchronized(lock) {
            val was = wedged >= MAX_WEDGED
            wedged--
            startIfNeeded(); lock.notifyAll()
            was && wedged < MAX_WEDGED
        }
        if (resumed) onPaused(false)
    }

    fun close() {
        synchronized(lock) { closed = true; queue.clear(); lock.notifyAll() }
        timer.shutdownNow()
    }

    companion object { const val MAX_WEDGED = 2 }
}
