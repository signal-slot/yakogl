#version 100
precision highp float;
uniform vec4 frag[14];
uniform mat3 m;
uniform sampler2D tex;
varying vec2 p;
#define M mat3(frag[0].xyz, frag[1].xyz, frag[2].xyz)
void main(){ vec4 r; gl_FragColor = frag[6]; return; gl_FragColor = r; }
