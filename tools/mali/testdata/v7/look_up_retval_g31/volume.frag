#version 300 es
precision highp float;
in vec4 v;
uniform vec4 u;
uniform mat4 m;
uniform mat3 m3;
uniform float f;
uniform highp sampler3D s;
out vec4 o;
void main() {
    o = textureProj(s, normalize(m * v) + m * u);
}
