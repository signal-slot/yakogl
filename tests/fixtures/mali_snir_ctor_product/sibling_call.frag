#version 100
precision highp float;
uniform vec4 frag[14];
uniform sampler2D tex;
varying vec2 p;
#define M mat3(frag[0].xyz, frag[1].xyz, frag[2].xyz)
void main(){ gl_FragColor = vec4(max(p.x,p.y) + length(max(p,0.0))); }
