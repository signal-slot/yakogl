#version 100
attribute highp vec4 a_position;
varying highp vec4 v_smooth;
varying highp vec4 v_mix;
varying highp vec4 v_angle;
varying highp vec4 v_comp;
varying highp vec4 v_step;

void main()
{
    const vec4 s = smoothstep(vec4(0.1, -0.3, 0.25, 2.0), vec4(0.7, 0.9, 0.3, 1.0), vec4(0.33, 0.123, 0.2791, 1.5));
    const vec4 x = mix(vec4(0.3, -1.7, 1000.0, 0.1), vec4(1.7, 2.9, -0.37, 0.2), vec4(0.1234, 0.77, 0.333, 0.5));
    const vec3 r = radians(vec3(37.3, -123.4, 0.7));
    const float d = degrees(1.234);
    const vec2 c0 = matrixCompMult(mat2(0.1, 0.3, 0.7, 1.9), mat2(0.3, 0.7, 1.1, 2.3))[0];
    const vec2 c1 = matrixCompMult(mat2(0.1, 0.3, 0.7, 1.9), mat2(0.3, 0.7, 1.1, 2.3))[1];
    const vec3 t = step(vec3(0.5, 0.25, 0.3), vec3(0.5, 0.2, 0.31));
    v_smooth = a_position * s;
    v_mix = a_position * x;
    v_angle = a_position * vec4(r, d);
    v_comp = a_position * vec4(c0, c1);
    v_step = a_position * vec4(t, smoothstep(0.2, 0.9, 0.61));
    gl_Position = a_position;
}
