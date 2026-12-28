#version 300 es
precision highp float;
precision highp int;
in highp vec4 v; in mediump vec4 m;
layout(location=0) out mediump vec4 o;
void main(){ gl_FragDepth=gl_FragCoord.z*0.5; o=v; }
