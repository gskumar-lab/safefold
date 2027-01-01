package com.safefold.app

enum class FolderRecipeUi(val label: String, val subtitle: String) {
    NOTES("Notes & Knowledge", "Markdown, Obsidian, Markor — ignores app cache"),
    FINANCE("Finance & Ledgers", "Journals, expense trackers — strict safety checks"),
    BOOKS("Books & eBooks", "PDFs & EPUBs — downloads books on tap to save space"),
    GENERAL("General Folder", "Personal files & documents"),
}

data class SyncedFolderUi(
    val id: String,
    val name: String,
    val localPath: String,
    val remoteUrl: String?,
    val recipe: FolderRecipeUi,
    val spaceSaverEnabled: Boolean = true,
    val wifiOnly: Boolean = true,
    val statusText: String = "Synced • Just now",
    val unresolvedConflicts: Int = 0,
)
