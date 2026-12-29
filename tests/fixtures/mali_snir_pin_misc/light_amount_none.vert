uniform mat4 u_modelviewMatrix;
uniform mat4 u_modelviewProjectionMatrix;
uniform mat3 u_normalMatrix;

attribute vec4 a_position;
attribute vec3 a_normal;

varying vec3 v_color;

void main()
{
    v_color = vec3(0.0);
    gl_Position = u_modelviewProjectionMatrix * a_position;
}
