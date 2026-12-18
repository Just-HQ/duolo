package io.duolo.app.core

import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Test

/** A form an agent asks in chat mode is filled in as on the desktop: the cases in the contract (`forms`). Same as iOS (FormTests.swift). */
class FormTest {
    private val contract = Repo.json("mobile/contract/behavior.json").at("forms")

    private fun JsonElement.name() = jsonObject.getValue("name").jsonPrimitive.content
    private fun JsonElement.question() = WireJson.decodeFromJsonElement(FormQuestion.serializer(), jsonObject.getValue("question"))
    private fun JsonElement.answer(key: String) = WireJson.decodeFromJsonElement(FormAnswer.serializer(), jsonObject.getValue(key))

    @Test
    fun answersFitAsTheContractSays() {
        for (c in contract.at("fits").jsonArray) {
            assertEquals(c.name(), c.jsonObject.getValue("out").jsonPrimitive.boolean, c.answer("answer").fits(c.question()))
        }
    }

    @Test
    fun editorKeepsIndentation() {
        val question = contract.at("fits").jsonArray.map { it.question() }.first { it.textInput?.multiline == true }
        val answer = FormAnswer(text = question.textInput!!.prefill)
        assertEquals("  First\n  Second\n", answer.sent(question).text)
    }

    @Test
    fun tapsTickAndPick() {
        for (c in contract.at("toggle").jsonArray) {
            val option = c.jsonObject.getValue("option").jsonPrimitive.int
            assertEquals(c.name(), c.answer("out"), c.answer("answer").toggled(option, c.question()))
        }
    }

    @Test
    fun wordsGoWithTheTicksOrStandInstead() {
        for (c in contract.at("write").jsonArray) {
            val text = c.jsonObject.getValue("text").jsonPrimitive.content
            assertEquals(c.name(), c.answer("out"), c.answer("answer").written(text, c.question()))
        }
    }
}
