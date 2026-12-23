package org.parlour.phone

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier

@Composable internal fun ShelfCard(modifier: Modifier, click: () -> Unit, content: @Composable () -> Unit) {
    Column(modifier.clickable(onClick = click)) { content() }
}
