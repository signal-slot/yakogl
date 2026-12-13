#version 300 es
flat in highp ivec4 v;
layout(location = 0) out highp ivec4 o;
void main() { o = v; }
