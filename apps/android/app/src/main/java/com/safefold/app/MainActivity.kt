package com.safefold.app

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        SyncWorker.schedule(this, intervalMinutes = 15, wifiOnly = true)

        setContent {
            MaterialTheme {
                SafeFoldAndroidApp(
                    hasAllFilesPermission = { hasStorageAccess() },
                    onRequestStoragePermission = { requestStorageAccess() },
                )
            }
        }
    }

    private fun hasStorageAccess(): Boolean {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Environment.isExternalStorageManager()
        } else {
            true
        }
    }

    private fun requestStorageAccess() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val intent = Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION).apply {
                data = Uri.parse("package:$packageName")
            }
            startActivity(intent)
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SafeFoldAndroidApp(
    hasAllFilesPermission: () -> Boolean,
    onRequestStoragePermission: () -> Unit,
) {
    var onboarded by remember { mutableStateOf(false) }
    var wifiOnly by remember { mutableStateOf(true) }
    val folders = remember {
        mutableStateListOf(
            SyncedFolderUi(
                id = "notes",
                name = "Personal Notes",
                localPath = "/storage/emulated/0/Documents/Notes",
                remoteUrl = null,
                recipe = FolderRecipeUi.NOTES,
            ),
            SyncedFolderUi(
                id = "finances",
                name = "Expenses & Ledger",
                localPath = "/storage/emulated/0/Documents/Finances",
                remoteUrl = null,
                recipe = FolderRecipeUi.FINANCE,
            ),
        )
    }

    Scaffold(
        topBar = {
            TopAppBar(title = { Text("SafeFold") })
        }
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (!hasAllFilesPermission()) {
                Card(modifier = Modifier.fillMaxWidth()) {
                    Column(modifier = Modifier.padding(16.dp)) {
                        Text(
                            "Allow Folder Access",
                            style = MaterialTheme.typography.titleMedium,
                        )
                        Spacer(Modifier.height(4.dp))
                        Text(
                            "SafeFold needs folder access so your Obsidian, Ledger, and eBook apps can open synced files directly.",
                            style = MaterialTheme.typography.bodyMedium,
                        )
                        Spacer(Modifier.height(8.dp))
                        Button(onClick = onRequestStoragePermission) {
                            Text("Grant Access")
                        }
                    }
                }
            }

            if (!onboarded) {
                OnboardingChecklistCard(
                    folders = folders,
                    onStartSync = { onboarded = true },
                )
            } else {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text("Sync on Wi-Fi only (Recommended)")
                    Switch(checked = wifiOnly, onCheckedChange = { wifiOnly = it })
                }

                LazyColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    items(folders, key = { it.id }) { folder ->
                        Card(modifier = Modifier.fillMaxWidth()) {
                            Column(modifier = Modifier.padding(16.dp)) {
                                Text(folder.name, style = MaterialTheme.typography.titleMedium)
                                Text(folder.localPath, style = MaterialTheme.typography.bodySmall)
                                Spacer(Modifier.height(4.dp))
                                Text(
                                    "${folder.statusText} • Space-Saver ON",
                                    style = MaterialTheme.typography.bodyMedium,
                                )
                                Spacer(Modifier.height(8.dp))
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Button(onClick = { /* triggers Foreground Sync */ }) {
                                        Text("Sync Now")
                                    }
                                    OutlinedButton(onClick = { /* opens Past Versions */ }) {
                                        Text("Past Versions")
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun OnboardingChecklistCard(
    folders: List<SyncedFolderUi>,
    onStartSync: () -> Unit,
) {
    Card(modifier = Modifier.fillMaxWidth()) {
        Column(modifier = Modifier.padding(16.dp)) {
            Text(
                "2-Click Setup: Choose Folders to Sync",
                style = MaterialTheme.typography.titleMedium,
            )
            Spacer(Modifier.height(4.dp))
            Text(
                "Space-Saver mode keeps phone storage light and downloads large books on tap.",
                style = MaterialTheme.typography.bodySmall,
            )
            Spacer(Modifier.height(8.dp))
            folders.forEach { folder ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(checked = true, onCheckedChange = {})
                    Column {
                        Text(folder.name)
                        Text(folder.recipe.subtitle, style = MaterialTheme.typography.bodySmall)
                    }
                }
            }
            Spacer(Modifier.height(12.dp))
            Button(
                onClick = onStartSync,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text("Start Syncing Selected")
            }
        }
    }
}
