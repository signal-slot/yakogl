#version 100
precision highp float;
uniform vec4 frag[14];
uniform mat3 m;
uniform sampler2D tex;
varying vec2 p;
#define M mat3(frag[0].xyz, frag[1].xyz, frag[2].xyz)
void main(){ vec2 pt = (m * vec3(p,1.0)).xy; gl_FragColor = texture2D(tex, pt); }
