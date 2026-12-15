#version 100
/* Vertex shader of gm2_celop_1..3 (plan #508 study-op-cel; an original reduction, no glmark2 text): a position and
 * a normal attribute, the normal as the one varying vec3 the fragment shaders read. */
attribute vec3 position;
attribute vec3 normal;
varying vec3 Normal;
void main(void) {
    Normal = normal;
    gl_Position = vec4(position, 1.0);
}
