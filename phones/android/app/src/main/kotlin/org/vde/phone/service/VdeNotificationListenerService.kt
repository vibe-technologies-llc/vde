package org.vde.phone.service

import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification

class VdeNotificationListenerService : NotificationListenerService() {
    override fun onListenerConnected() {
        super.onListenerConnected()
        instance = this
        onConnectedCallback?.invoke(this)
    }

    override fun onListenerDisconnected() {
        super.onListenerDisconnected()
        if (instance === this) {
            instance = null
        }
        onDisconnectedCallback?.invoke()
    }

    override fun onNotificationPosted(sbn: StatusBarNotification?) {
        super.onNotificationPosted(sbn)
        if (sbn != null) {
            onPostedCallback?.invoke(sbn)
        }
    }

    override fun onNotificationRemoved(sbn: StatusBarNotification?) {
        super.onNotificationRemoved(sbn)
        if (sbn != null) {
            onRemovedCallback?.invoke(sbn)
        }
    }

    companion object {
        @Volatile
        var instance: VdeNotificationListenerService? = null

        @Volatile
        var onConnectedCallback: ((VdeNotificationListenerService) -> Unit)? = null

        @Volatile
        var onDisconnectedCallback: (() -> Unit)? = null

        @Volatile
        var onPostedCallback: ((StatusBarNotification) -> Unit)? = null

        @Volatile
        var onRemovedCallback: ((StatusBarNotification) -> Unit)? = null
    }
}
