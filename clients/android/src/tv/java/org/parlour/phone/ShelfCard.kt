package org.parlour.phone

import androidx.compose.foundation.layout.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Card
import androidx.tv.material3.CardDefaults
import androidx.compose.ui.graphics.Color

@Composable internal fun ShelfCard(modifier: Modifier, click: () -> Unit, content: @Composable () -> Unit) {
    Card(onClick = click, modifier = modifier.width(112.dp),
        colors = CardDefaults.colors(containerColor = Color(0xff171c2a), focusedContainerColor = Color(0xff39435b)),
        scale = CardDefaults.scale(focusedScale = 1f)) {
        Column(Modifier.padding(6.dp)) { content() }
    }
}
