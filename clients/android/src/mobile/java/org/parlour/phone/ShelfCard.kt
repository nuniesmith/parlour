package org.parlour.phone

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

@Composable internal fun ShelfCard(modifier: Modifier, click: () -> Unit, content: @Composable () -> Unit) {
    Column(modifier.width(126.dp).clickable(onClick = click)) { content() }
}
