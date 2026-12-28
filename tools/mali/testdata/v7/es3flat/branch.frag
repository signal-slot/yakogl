#version 300 es
precision highp float; precision highp int;
flat in highp int v; layout(location=0) out highp vec4 o; void main(){ o=v==1?vec4(1.0):vec4(0.5); }
