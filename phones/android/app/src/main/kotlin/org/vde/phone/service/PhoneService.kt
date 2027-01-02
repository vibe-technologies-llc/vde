package org.vde.phone.service

import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.net.wifi.WifiInfo
import android.os.Build
import android.os.IBinder
import java.net.Inet6Address
import java.net.InetAddress
import org.vde.phone.VdeApplication
import vde.bridge.serviceType

class PhoneService : Service() {
    private lateinit var controller: PhoneController
    private var connectivityManager: ConnectivityManager? = null
    private var nsdManager: NsdManager? = null
    private var networkCallback: ConnectivityManager.NetworkCallback? = null
    private var discoveryListener: NsdManager.DiscoveryListener? = null
    private var boundWifiNetwork: Network? = null

    override fun onCreate() {
        super.onCreate()
        controller = (application as VdeApplication).controller
        controller.ensureStarted()

        val notification = controller.notifications.buildConnectionNotification(controller.state.value.activeComputer)

        startForeground(
            PhoneNotifications.ID_CONNECTION,
            notification,
            ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE,
        )

        registerNetworkWatcher()
        startNsdDiscovery()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        controller.ensureStarted()
        controller.notifications.updateConnectionNotification(controller.state.value.activeComputer)
        return START_STICKY
    }

    override fun onDestroy() {
        stopNsdDiscovery()
        unregisterNetworkWatcher()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun registerNetworkWatcher() {
        val cm = getSystemService(ConnectivityManager::class.java) ?: return

        connectivityManager = cm

        val request =
            NetworkRequest.Builder()
                .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
                .addTransportType(NetworkCapabilities.TRANSPORT_ETHERNET)
                .addTransportType(NetworkCapabilities.TRANSPORT_VPN)
                .build()

        val callback =
            object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    val caps = cm.getNetworkCapabilities(network)

                    updateWifiBinding(cm, network, caps)
                    controller.onNetworkChanged(extractNetworkName(caps))
                }

                override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
                    updateWifiBinding(cm, network, caps)
                    controller.onNetworkChanged(extractNetworkName(caps))
                }

                override fun onLost(network: Network) {
                    if (boundWifiNetwork == network) {
                        boundWifiNetwork = null
                        runCatching { cm.bindProcessToNetwork(null) }
                    }

                    controller.onNetworkChanged(null)
                }
            }

        networkCallback = callback
        runCatching { cm.registerNetworkCallback(request, callback) }
    }

    private fun updateWifiBinding(
        cm: ConnectivityManager,
        network: Network,
        caps: NetworkCapabilities?,
    ) {
        if (caps == null) {
            return
        }

        val isWifi = caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)
        val hasInternet = caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)

        if (isWifi && !hasInternet) {
            boundWifiNetwork = network
            runCatching { cm.bindProcessToNetwork(network) }
        } else if (boundWifiNetwork == network && hasInternet) {
            boundWifiNetwork = null
            runCatching { cm.bindProcessToNetwork(null) }
        }
    }

    private fun extractNetworkName(caps: NetworkCapabilities?): String? {
        if (caps == null) {
            return null
        }

        if (caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) {
            return "VPN"
        }

        val wifiInfo = caps.transportInfo as? WifiInfo
        val rawSsid = wifiInfo?.ssid?.trim('"')

        if (!rawSsid.isNullOrBlank() && rawSsid != "<unknown ssid>") {
            return rawSsid
        }

        if (caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) {
            return "Wi-Fi"
        }

        if (caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)) {
            return "Ethernet"
        }

        return null
    }

    private fun unregisterNetworkWatcher() {
        val cm = connectivityManager
        val cb = networkCallback

        if (cm != null && cb != null) {
            runCatching { cm.unregisterNetworkCallback(cb) }
        }

        if (cm != null && boundWifiNetwork != null) {
            runCatching { cm.bindProcessToNetwork(null) }
        }

        networkCallback = null
        boundWifiNetwork = null
    }

    private fun startNsdDiscovery() {
        val nsd = getSystemService(NsdManager::class.java) ?: return

        nsdManager = nsd

        val rawServiceType = runCatching { serviceType() }.getOrDefault("_vde-phone._tcp.")
        val nsdType = rawServiceType.trimEnd('.')
        val listener =
            object : NsdManager.DiscoveryListener {
                override fun onDiscoveryStarted(regType: String) = Unit

                override fun onServiceFound(serviceInfo: NsdServiceInfo) {
                    resolveService(nsd, serviceInfo)
                }

                override fun onServiceLost(serviceInfo: NsdServiceInfo) {
                    controller.onServiceLost(serviceInfo.serviceName)
                }

                override fun onDiscoveryStopped(serviceType: String) = Unit

                override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) = Unit

                override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) = Unit
            }

        discoveryListener = listener
        runCatching { nsd.discoverServices(nsdType, NsdManager.PROTOCOL_DNS_SD, listener) }
    }

    @Suppress("DEPRECATION")
    private fun resolveService(nsd: NsdManager, info: NsdServiceInfo) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            runCatching {
                nsd.registerServiceInfoCallback(
                    info,
                    { it.run() },
                    object : NsdManager.ServiceInfoCallback {
                        override fun onServiceInfoCallbackRegistrationFailed(errorCode: Int) = Unit

                        override fun onServiceUpdated(updated: NsdServiceInfo) {
                            val places = formatPlaces(updated.hostAddresses, updated.port)

                            controller.onServiceFound(updated.serviceName, places)
                            runCatching { nsd.unregisterServiceInfoCallback(this) }
                        }

                        override fun onServiceLost() = Unit

                        override fun onServiceInfoCallbackUnregistered() = Unit
                    },
                )
            }
        } else {
            runCatching {
                nsd.resolveService(
                    info,
                    object : NsdManager.ResolveListener {
                        override fun onResolveFailed(serviceInfo: NsdServiceInfo, errorCode: Int) = Unit

                        override fun onServiceResolved(resolved: NsdServiceInfo) {
                            val host = resolved.host ?: return
                            val places = formatPlaces(listOf(host), resolved.port)

                            controller.onServiceFound(resolved.serviceName, places)
                        }
                    },
                )
            }
        }
    }

    private fun formatPlaces(addresses: List<InetAddress>, port: Int): List<String> =
        addresses.mapNotNull { addr ->
            val host = addr.hostAddress ?: return@mapNotNull null

            if (addr is Inet6Address) {
                "[$host]:$port"
            } else {
                "$host:$port"
            }
        }

    private fun stopNsdDiscovery() {
        val nsd = nsdManager
        val listener = discoveryListener

        if (nsd != null && listener != null) {
            runCatching { nsd.stopServiceDiscovery(listener) }
        }

        discoveryListener = null
    }

    companion object {
        fun startIfAllowed(context: Context) {
            val intent = Intent(context, PhoneService::class.java)

            try {
                context.startForegroundService(intent)
            } catch (_: SecurityException) {
            } catch (_: IllegalStateException) {
            }
        }
    }
}
