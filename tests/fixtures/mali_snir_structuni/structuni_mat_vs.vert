attribute highp vec4 a_position;
varying mediump vec4 v_color;

struct M {
    highp mat2 m2;
    highp vec4 v;
    highp mat3 m3;
    highp mat4 m4;
};
uniform M u;

highp float compare_mat3(highp mat3 a, highp mat3 b)
{
    return a[0] == b[0] && a[1] == b[1] && a[2] == b[2] ? 1.0 : 0.0;
}

void main()
{
    gl_Position = a_position + u.m4[3];
    v_color = vec4(u.m3[2], u.m2[1].y) * u.v.x;
    v_color.w *= compare_mat3(u.m3, mat3(1.0));
}
