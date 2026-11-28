#version 100
/* Vertex shader of the gm2_negneg_* reductions: a position attribute, a
 * vec4 position and a vec3 normal varying, as shading's phong and cel pass
 * them to their fragment shaders. */
attribute vec4 position;
varying vec4 vertex_position;
varying vec3 vertex_normal;
void main(void) {
    vertex_position = position * 0.5;
    vertex_normal = position.zyx;
    gl_Position = position;
}
