#version 300 es
precision mediump float;
precision mediump int;
in highp vec4 v; in mediump vec4 m;
layout(location=0) out mediump vec4 o;
void main(){ o=gl_FragCoord==v? vec4(1.0):vec4(0.0); }
