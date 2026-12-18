attribute highp vec4 a_position;
attribute highp vec4 a_in0;
uniform highp mat4 u_mat;
varying mediump vec4 v_color;
invariant gl_Position;

void main()
{
    gl_Position = u_mat * vec4(a_position.x, 0.0, 0.0, a_position.w);
    v_color = a_in0;
}
