#version 300 es
precision highp float; precision highp int;
in highp vec4 w; layout(location=0) out highp ivec4 o; void main(){ gl_FragDepth=w.x; o=ivec4(w); }
