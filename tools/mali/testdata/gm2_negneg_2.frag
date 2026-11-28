#version 100
/* A dot product of two different negated varyings: each lane's product
 * multiplies two negations of different values. */
precision mediump float;
varying vec4 vertex_position;
varying vec3 vertex_normal;
void main(void)
{
    float d = dot(-vertex_position.xyz, -vertex_normal);
    gl_FragColor = vec4(d, vertex_normal.yz, 1.0);
}
