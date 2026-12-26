#version 100
precision highp float;
uniform vec4 u;
uniform vec4 w;
uniform mat3 m;
uniform sampler2D tex;
varying vec2 p;
void main(){ vec2 sc = abs((m * vec3(p,1.0)).xy) - u.xy; gl_FragColor = vec4(sc * u.zw, 0.0, 1.0); }
