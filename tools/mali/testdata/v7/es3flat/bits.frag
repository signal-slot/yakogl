#version 300 es
precision highp float; precision highp int;
flat in highp float a; layout(location = 0) out highp uint o_c;
void main() { o_c = floatBitsToUint(a); }
