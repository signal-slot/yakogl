attribute highp vec4 a_position;
attribute highp vec4 a_in0;
uniform highp mat3 u_mat;
varying mediump vec4 v_color;
invariant gl_Position;

void main()
{
    gl_Position = vec4(u_mat * vec3(a_position.x, 0.0, a_position.z), 1.0);
    v_color = a_in0;
}
