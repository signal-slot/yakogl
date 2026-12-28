#version 300 es
precision mediump float;
precision mediump int;
in highp vec4 v; in mediump vec4 m;
layout(location=0) out mediump vec4 o;
void main(){ if(gl_FragCoord.x<20.0) discard; o=v; }
