#version 100
/* The eye direction of shading phong 8a64 and cel fea0: normalize of a
 * negated varying, whose dot product multiplies two negations. */
precision mediump float;
varying vec4 vertex_position;
varying vec3 vertex_normal;
void main(void)
{
    vec3 eye_direction = normalize(-vertex_position.xyz);
    gl_FragColor = vec4(eye_direction, 1.0);
}
