#version 100
/* Vertex shader of gm2_celop_4 (plan #508 study-op-cel; an original reduction, no glmark2 text): a surface normal
 * and an eye-space position as two varyings, the position from a model-view matrix. */
attribute vec3 position;
attribute vec3 normal;
uniform mat4 mvp;
uniform mat4 mv;
varying vec3 Nrm;
varying vec4 Eye;
void main(void) {
    Nrm = normal;
    Eye = mv * vec4(position, 1.0);
    gl_Position = mvp * vec4(position, 1.0);
}
