#version 300 es
precision mediump float;
precision mediump int;
in highp vec4 v; in mediump vec4 m;
layout(location=0) out mediump vec4 o;
void main(){ mediump vec4 c=gl_FragCoord; o=c*m; }
